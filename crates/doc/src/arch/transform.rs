//! Moving, turning, mirroring and copying the objects of an [`ArchModel`] in plan.

use std::collections::{BTreeSet, HashMap};

use super::{
    ArchId, ArchModel, CornerWindow, CounterRef, ElectricalDevice, FurnishingHost, Hinge, Opening, RailingHost, RoomType, Surface, Swing, WallEnd,
};
use super::{electrical::WallSide, paint::Side};
use cadcraft_geom::{Mat3, Vec2};

/// An object by kind (as [`super::ArchObject::kind`] spells it) and id.
pub type ObjectId = (&'static str, ArchId);

/// A rigid transform of the plan, with what turned things need of it.
#[derive(Clone, Copy, Debug)]
pub struct Placing {
    m: Mat3,
    /// The angle of the image of the x axis, in degrees.
    turn: f64,
    mirror: bool,
}

impl Placing {
    /// `None` when `m` changes sizes: building parts keep theirs.
    pub fn new(m: &Mat3) -> Option<Placing> {
        let (x, y) = (m.apply_vec(Vec2::new(1.0, 0.0)), m.apply_vec(Vec2::new(0.0, 1.0)));
        let rigid = (x.len() - 1.0).abs() < 1e-9 && (y.len() - 1.0).abs() < 1e-9 && x.dot(y).abs() < 1e-9 && m.apply(Vec2::ZERO).is_finite();
        rigid.then(|| Placing { m: *m, turn: m.rotation().to_degrees(), mirror: m.is_mirroring() })
    }

    fn at(&self, p: &mut Vec2) {
        *p = self.m.apply(*p);
    }

    fn points(&self, ps: &mut [Vec2]) {
        ps.iter_mut().for_each(|p| self.at(p));
    }

    /// The image of a direction given in degrees.
    fn degrees(&self, a: f64) -> f64 {
        let r = if self.mirror { self.turn - a } else { a + self.turn }.rem_euclid(360.0);
        if r.is_finite() && r < 360.0 { r + 0.0 } else { 0.0 }
    }

    /// The image of the direction of a width axis whose depth axis is a quarter turn on from it: the
    /// depth goes where the transform takes it, and the width stays a quarter turn before it.
    fn width_axis(&self, a: f64) -> f64 {
        self.degrees(if self.mirror { a + 180.0 } else { a })
    }

    /// A closed outline and what is stored for each of its edges (vertex `i` to `i + 1`). A mirrored
    /// outline runs the other way round, so it still turns the way it did.
    fn ring<T: Clone + Default>(&self, ring: &mut [Vec2], edges: &mut Vec<T>) {
        self.points(ring);
        if self.mirror {
            ring.reverse();
            if !edges.is_empty() {
                let n = ring.len();
                *edges = (0..n).map(|k| edges.get((2 * n - 2 - k) % n).cloned().unwrap_or_default()).collect();
            }
        }
    }

    fn outline(&self, ring: &mut [Vec2]) {
        self.ring::<()>(ring, &mut Vec::new());
    }

    /// Turn `o`'s hand to a wall that ran along `was` and now runs along `now`: the hinge stays at
    /// the jamb and the swing on the side the transform takes them to.
    pub fn opening(&self, o: &mut Opening, was: Vec2, now: Vec2) {
        if self.mirror || self.runs_back(was, now) {
            o.hinge = if o.hinge == Hinge::Left { Hinge::Right } else { Hinge::Left };
        }
        if self.changes_side(was, now) {
            // A mirrored plan reflects the sides an opening stands on, but its swing stays the
            // swing it was: the mirror turns the wall's ends, not the room's side.
            if !self.mirror {
                o.swing = if o.swing == Swing::In { Swing::Out } else { Swing::In };
            }
            o.face = o.face.map(|s| if s == Side::Left { Side::Right } else { Side::Left });
            for sides in [&mut o.sill_sides, &mut o.casing_sides].into_iter() {
                std::mem::swap(&mut sides.left, &mut sides.right);
            }
        }
        if self.mirror {
            o.joined = None;
            if let Some(corner) = &mut o.corner {
                corner.end = corner.end.other();
            }
        }
    }

    /// The side of a wall along `now` a device on `side` of a wall along `was` comes to.
    pub fn wall_side(&self, side: WallSide, was: Vec2, now: Vec2) -> WallSide {
        match (self.changes_side(was, now), side) {
            (false, side) => side,
            (true, WallSide::Left) => WallSide::Right,
            (true, WallSide::Right) => WallSide::Left,
        }
    }

    fn runs_back(&self, was: Vec2, now: Vec2) -> bool {
        self.m.apply_vec(was).dot(now) < 0.0
    }

    fn changes_side(&self, was: Vec2, now: Vec2) -> bool {
        self.m.apply_vec(was.perp()).dot(now.perp()) < 0.0
    }
}

/// What a transform did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    /// Each object with the one it became: itself, or its copy.
    pub made: Vec<(ObjectId, ObjectId)>,
    /// Objects that only go where what they belong to goes.
    pub left: Vec<ObjectId>,
}

impl Placed {
    /// What the object `id` of `kind` became.
    pub fn of(&self, kind: &str, id: ArchId) -> Option<ArchId> {
        self.made.iter().find(|((k, i), _)| *k == kind && *i == id).map(|(_, (_, now))| *now)
    }
}

/// Kinds in the order they are done: what others hang from comes first.
const ORDER: [&str; 18] = [
    "wall",
    "opening",
    "electrical",
    "room",
    "stair",
    "railing",
    "roof",
    "dormer",
    "tray",
    "cabinet",
    "fixture",
    "countertop",
    "backsplash",
    "soffit",
    "lightfixture",
    "plant",
    "moldingline",
    "view",
];

/// Edit the row `$id` of `$rows` in place, or push a changed copy with `$push`; the id it has now.
macro_rules! place {
    ($model:expr, $rows:ident, $push:ident, $id:expr, $copy:expr, $change:expr) => {{
        let mut row = $model.$rows.iter().find(|x| x.id == $id)?.clone();
        #[allow(clippy::redundant_closure_call)]
        $change(&mut row);
        if $copy {
            Some($model.$push(row))
        } else {
            let slot = $model.$rows.iter_mut().find(|x| x.id == $id)?;
            *slot = row;
            Some($id)
        }
    }};
}

impl ArchModel {
    /// Transform, or copy, the objects `objs`, with everything on them: a wall takes its openings and
    /// devices, a stair its railings and well, a deck its railings, a room its trays with their strip
    /// lights, cabinets the countertop and soffit made over them. A copy has its original's paint.
    ///
    /// Left alone and told in [`Placed::left`]: openings and devices whose wall is not among `objs` (they
    /// can only slide along a wall), and what follows from other things (connections, foundations, an
    /// Open Below room under a stair, a railing on a stair or deck).
    pub fn transform_objects(&mut self, objs: &[ObjectId], by: &Placing, copy: bool) -> Placed {
        let mut all: BTreeSet<ObjectId> = objs.iter().copied().filter(|(kind, id)| self.object_layer(kind, *id).is_some()).collect();
        self.add_dependents(&mut all, copy);
        let areas = if copy { Vec::new() } else { self.frame_areas_with(&all) };
        let mut out = Placed::default();
        let mut now: HashMap<ObjectId, ArchId> = HashMap::new();
        for kind in ORDER {
            for (_, id) in all.iter().filter(|(k, _)| *k == kind) {
                match self.place_one(kind, *id, by, copy, &now) {
                    Some(new) => {
                        now.insert((kind, *id), new);
                        out.made.push(((kind, *id), (kind, new)));
                    }
                    None => out.left.push((kind, *id)),
                }
            }
        }
        out.left.extend(all.iter().filter(|(k, _)| !ORDER.contains(k)));
        if copy {
            self.copy_paint(&now);
            self.copy_status(&now);
        }
        for i in areas {
            if let Some(a) = self.frame.as_mut().and_then(|f| f.areas.get_mut(i)) {
                by.points(&mut a.ring);
            }
        }
        out
    }

    /// The areas (by index) that show the framing of what is in `all`: every wall they hold is, or, in an area that
    /// holds none, the walls go round it.
    fn frame_areas_with(&self, all: &BTreeSet<ObjectId>) -> Vec<usize> {
        let areas = self.frame.iter().flat_map(|f| &f.areas).enumerate();
        let goes = |a: &super::FrameArea| {
            let held: Vec<&super::Wall> = self.walls.iter().filter(|w| a.holds(w.base_level, w.start.mid(w.end))).collect();
            if !held.is_empty() {
                return held.iter().all(|w| all.contains(&("wall", w.id)));
            }
            let mut round = cadcraft_geom::Bounds2::EMPTY;
            self.walls.iter().filter(|w| all.contains(&("wall", w.id))).for_each(|w| [w.start, w.end].iter().for_each(|p| round.add(*p)));
            a.ring.iter().all(|p| round.contains(*p))
        };
        areas.filter(|(_, a)| goes(a)).map(|(i, _)| i).collect()
    }

    fn push_plant(&mut self, mut p: super::Plant) -> ArchId {
        p.id = ArchId(self.next_plant_id);
        self.next_plant_id = self.next_plant_id.saturating_add(1);
        let id = p.id;
        self.plants.push(p);
        id
    }

    fn push_light(&mut self, mut l: super::LightFixture) -> ArchId {
        l.id = ArchId(self.next_light_id);
        self.next_light_id = self.next_light_id.saturating_add(1);
        let id = l.id;
        self.lights.push(l);
        id
    }

    /// Add to `all` what goes along with the objects in it.
    fn add_dependents(&self, all: &mut BTreeSet<ObjectId>, copy: bool) {
        let has = |all: &BTreeSet<ObjectId>, kind, id| all.contains(&(kind, id));
        let mut more: Vec<ObjectId> = Vec::new();
        more.extend(self.openings.iter().filter(|o| has(all, "wall", o.host)).map(|o| ("opening", o.id)));
        more.extend(self.electrical.iter().filter(|e| has(all, "wall", e.wall)).map(|e| ("electrical", e.id)));
        more.extend(self.railings.iter().filter(|r| self.railing_host(r).is_some_and(|h| all.contains(&h))).map(|r| ("railing", r.id)));
        more.extend(self.trays.iter().filter(|t| has(all, "room", t.room)).map(|t| ("tray", t.id)));
        let over = |ids: &[ArchId]| !ids.is_empty() && ids.iter().all(|c| has(all, "cabinet", *c));
        more.extend(self.countertops.iter().filter(|c| over(&c.cabinets)).map(|c| ("countertop", c.id)));
        more.extend(self.soffits.iter().filter(|s| over(&s.over)).map(|s| ("soffit", s.id)));
        all.extend(more);
        let strips: Vec<ObjectId> =
            self.lights.iter().filter(|l| l.tray.is_some_and(|t| has(all, "tray", t))).map(|l| ("lightfixture", l.id)).collect();
        all.extend(strips);
        if copy {
            let copied = |b: &super::Backsplash| {
                let counter = match b.counter {
                    Some(CounterRef::Cabinet(id)) => has(all, "cabinet", id),
                    Some(CounterRef::Countertop(id)) => has(all, "countertop", id),
                    None => false,
                };
                counter && b.wall.is_none_or(|w| has(all, "wall", w))
            };
            let splashes: Vec<ObjectId> = self.backsplashes.iter().filter(|b| copied(b)).map(|b| ("backsplash", b.id)).collect();
            all.extend(splashes);
        }
    }

    /// The stair or deck a railing belongs to.
    pub fn railing_host(&self, r: &super::Railing) -> Option<ObjectId> {
        let kind = if r.host == RailingHost::Deck { "room" } else { "stair" };
        r.follows.map(|id| (kind, id)).filter(|(kind, id)| self.object_layer(kind, *id).is_some())
    }

    /// Transform or copy one object; `None` when it cannot go by itself. `now` has what was done before it.
    fn place_one(&mut self, kind: &str, id: ArchId, by: &Placing, copy: bool, now: &HashMap<ObjectId, ArchId>) -> Option<ArchId> {
        let new = |kind: &'static str, id: ArchId| now.get(&(kind, id)).copied();
        match kind {
            "wall" => {
                let w = self.walls.iter().find(|w| w.id == id)?;
                let long = w.length();
                place!(self, walls, push_wall, id, copy, |w: &mut super::Wall| {
                    by.wall(w);
                    if by.mirror {
                        if let Some(f) = w.framing.as_mut() {
                            super::frame_edits::reverse(&mut f.edits, long);
                        }
                    }
                })
            }
            "opening" => {
                let o = self.opening(id)?;
                let was_wall = self.wall(o.host)?;
                let (long, was) = (was_wall.length(), was_wall.end - was_wall.start);
                let host = new("wall", o.host)?;
                let now_wall = self.wall(host)?;
                let now = now_wall.end - now_wall.start;
                let new_id = place!(self, openings, push_opening, id, copy, |o: &mut Opening| {
                    o.host = host;
                    if by.mirror {
                        o.offset = long - o.offset;
                    }
                    if copy {
                        o.mull_group = o.mull_group.and_then(|g| new("opening", g));
                        if let Some(corner) = o.corner.take().map(|c| *c) {
                            match new("opening", corner.other) {
                                Some(other) => o.corner = Some(Box::new(CornerWindow { other, ..corner })),
                                None => {
                                    // Copied without its partner, it is an ordinary
                                    // window at the least distance from the end.
                                    o.offset = match corner.end {
                                        WallEnd::End => (long - 0.15 - o.rough_width / 2.0).clamp(0.0, long),
                                        WallEnd::Start => (0.15 + o.rough_width / 2.0).clamp(0.0, long),
                                    };
                                }
                            }
                        }
                    }
                    by.opening(o, was, now);
                })?;
                if copy {
                    if let Some(w) = self.walls.iter_mut().find(|w| w.id == host) {
                        if let Some(f) = w.framing.as_mut() {
                            for edit in f.edits.iter_mut() {
                                super::frame_edits::each_place_mut(edit, |p| {
                                    if let super::frame_edits::EditPlace::Opening { opening, .. } = p {
                                        if *opening == id {
                                            *opening = new_id;
                                        }
                                    }
                                });
                            }
                        }
                    }
                }
                Some(new_id)
            }
            "electrical" => {
                let wall = self.electrical.iter().find(|e| e.id == id)?.wall;
                let (host, long) = (new("wall", wall)?, self.wall(wall)?.length());
                place!(self, electrical, push_electrical, id, copy, |e: &mut ElectricalDevice| {
                    e.wall = host;
                    if by.mirror {
                        e.offset = long - e.offset;
                    }
                })
            }
            "room" => self.place_room(id, by, copy),
            "stair" => self.place_stair(id, by, copy),
            "railing" => {
                let r = self.railings.iter().find(|r| r.id == id)?;
                let host = match self.railing_host(r) {
                    Some((kind, host)) => Some(new(kind, host)?),
                    None => None,
                };
                place!(self, railings, push_railing, id, copy, |r: &mut super::Railing| {
                    by.points(&mut r.path);
                    r.follows = host.or(r.follows);
                    if by.mirror {
                        r.inset = -r.inset;
                        r.host = match r.host {
                            RailingHost::StairLeft => RailingHost::StairRight,
                            RailingHost::StairRight => RailingHost::StairLeft,
                            other => other,
                        };
                    }
                })
            }
            "roof" => place!(self, roofs, push_roof, id, copy, |r: &mut super::Roof| {
                by.roof(r);
                r.framing.iter_mut().flat_map(|f| &mut f.planes).for_each(|p| by.at(&mut p.at));
                if let Some(f) = r.framing.as_mut() {
                    super::frame_edits::map_points(&mut f.edits, |p| by.m.apply(p));
                }
                r.hand_edited = !r.manual;
                let onto = |w: Option<ArchId>| w.and_then(|w| if copy { new("wall", w) } else { Some(w) });
                r.planes.iter_mut().for_each(|p| p.eave_wall = onto(p.eave_wall));
                r.shape.low_wall = onto(r.shape.low_wall);
            }),
            "tray" => {
                let room = new("room", self.tray(id)?.room);
                if copy && room.is_none() {
                    return None;
                }
                place!(self, trays, push_tray, id, copy, |t: &mut super::Tray| {
                    by.outline(&mut t.polygon);
                    t.room = room.unwrap_or(t.room);
                    t.parent = t.parent.and_then(|p| if copy { new("tray", p) } else { Some(p) });
                })
            }
            _ => self.place_free(kind, id, by, copy, now),
        }
    }

    /// [`ArchModel::place_one`] for the kinds that stand by themselves.
    fn place_free(&mut self, kind: &str, id: ArchId, by: &Placing, copy: bool, now: &HashMap<ObjectId, ArchId>) -> Option<ArchId> {
        let new = |kind: &'static str, id: ArchId| now.get(&(kind, id)).copied();
        let mapped = |ids: &mut Vec<ArchId>| {
            if copy {
                *ids = ids.iter().filter_map(|c| new("cabinet", *c)).collect();
            }
        };
        match kind {
            "cabinet" => place!(self, cabinets, push_cabinet, id, copy, |c: &mut super::Cabinet| {
                by.at(&mut c.position);
                c.rotation = by.width_axis(c.rotation);
            }),
            "fixture" => place!(self, fixtures, push_fixture, id, copy, |f: &mut super::Fixture| {
                by.at(&mut f.position);
                f.rotation = by.width_axis(f.rotation);
            }),
            "countertop" => place!(self, countertops, push_countertop, id, copy, |c: &mut super::Countertop| {
                by.ring(&mut c.polygon, &mut c.edges);
                mapped(&mut c.cabinets);
            }),
            "backsplash" if copy => {
                let counter = match self.backsplash(id)?.counter? {
                    CounterRef::Cabinet(c) => CounterRef::Cabinet(new("cabinet", c)?),
                    CounterRef::Countertop(c) => CounterRef::Countertop(new("countertop", c)?),
                };
                place!(self, backsplashes, push_backsplash, id, copy, |b: &mut super::Backsplash| {
                    b.counter = Some(counter);
                    b.wall = b.wall.and_then(|w| new("wall", w));
                })
            }
            "soffit" => place!(self, soffits, push_soffit, id, copy, |s: &mut super::Soffit| {
                by.outline(&mut s.polygon);
                mapped(&mut s.over);
            }),
            "lightfixture" => place!(self, lights, push_light, id, copy, |l: &mut super::LightFixture| {
                by.at(&mut l.position);
                by.points(&mut l.path);
                if by.mirror {
                    // A strip shines to the right of the way it runs.
                    l.path.reverse();
                }
                l.rotation = by.degrees(l.rotation);
                l.tray = l.tray.and_then(|t| if copy { new("tray", t) } else { Some(t) });
            }),
            "dormer" => place!(self, dormers, push_dormer, id, copy, |d: &mut super::Dormer| by.at(&mut d.at)),
            "plant" => place!(self, plants, push_plant, id, copy, |p: &mut super::Plant| by.at(&mut p.position)),
            "moldingline" => place!(self, molding_lines, push_molding_line, id, copy, |l: &mut super::MoldingLine| {
                by.points(&mut l.points);
                if by.mirror {
                    (l.inset, l.flip) = (-l.inset, !l.flip);
                }
            }),
            // The drawing of an elevation or section moves to another place on the sheet of the plan; it
            // still looks the same way.
            "view" if !copy => {
                let v = self.views.iter_mut().find(|v| v.id == id)?;
                let mut at = Vec2::new(v.insert[0], v.insert[1]);
                by.at(&mut at);
                v.insert = [at.x, at.y];
                Some(id)
            }
            _ => None,
        }
    }

    /// The Open Below room a stair keeps goes with the stair.
    fn place_room(&mut self, id: ArchId, by: &Placing, copy: bool) -> Option<ArchId> {
        if self.stairs.iter().any(|s| s.well_room == Some(id)) {
            return None;
        }
        let room = self.room(id)?;
        let (level, was) = (room.level, room.polygon.clone());
        let open = room.room_type == RoomType::OpenBelow;
        let wells: Vec<Vec<Vec2>> =
            self.rooms.iter().filter(|r| r.level == level && r.room_type == RoomType::OpenBelow).map(|r| r.polygon.clone()).collect();
        let made = place!(self, rooms, push_room, id, copy, |r: &mut super::Room| {
            by.ring(&mut r.polygon, &mut r.deck_rails);
            // A hole of a well stays with the well.
            r.holes.retain(|h| !wells.iter().any(|w| same_corners(w, h)));
            r.holes.iter_mut().for_each(|h| by.outline(h));
            r.deck_boards = r.deck_boards.map(|a| by.degrees(a).rem_euclid(180.0));
            if let Some(c) = &mut r.ceiling_beams {
                c.direction = c.direction.map(|a| by.degrees(a).rem_euclid(180.0));
            }
            if let Some(f) = &mut r.framing {
                for way in [&mut f.joist_direction, &mut f.ceiling_joist_direction] {
                    *way = way.map(|a| by.degrees(a).rem_euclid(180.0));
                }
                super::frame_edits::map_points(&mut f.edits, |p| by.m.apply(p));
            }
        });
        if open {
            self.move_well(level, (!copy).then_some(was.as_slice()), made);
        } else if !copy {
            self.cut_wells(level);
        }
        made
    }

    fn place_stair(&mut self, id: ArchId, by: &Placing, copy: bool) -> Option<ArchId> {
        let stair = self.stair(id)?;
        let (level, was, below) = (stair.to_level, stair.well.clone(), stair.well_room);
        let made = place!(self, stairs, push_stair, id, copy, |s: &mut super::Stair| {
            by.at(&mut s.start);
            let direction = by.degrees(s.direction.to_degrees()).to_radians();
            s.direction = direction;
            by.outline(&mut s.well);
            if by.mirror {
                s.turn_radius = if s.turn_radius == 0.0 { 0.0 } else { -s.turn_radius };
                if s.shape != super::StairShape::Straight {
                    s.turn = s.turn.opposite();
                }
                std::mem::swap(&mut s.rail_left, &mut s.rail_right);
            }
        })?;
        let Some(room) = below.and_then(|r| self.room(r).cloned()) else { return Some(made) };
        let mut room = room;
        by.outline(&mut room.polygon);
        let room_id = if copy {
            let new = self.push_room(room);
            self.stairs.iter_mut().filter(|s| s.id == made).for_each(|s| s.well_room = Some(new));
            new
        } else {
            let id = room.id;
            self.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| *r = room.clone());
            id
        };
        self.move_well(level, (!copy).then_some(was.as_slice()), Some(room_id));
        Some(made)
    }

    /// Close the hole `was` in the rooms of `level` and cut the outline of the Open Below room `now`
    /// out of the room it lies in.
    fn move_well(&mut self, level: u32, was: Option<&[Vec2]>, now: Option<ArchId>) {
        if let Some(was) = was {
            self.rooms.iter_mut().filter(|r| r.level == level).for_each(|r| r.holes.retain(|h| !same_corners(h, was)));
        }
        if now.is_some() {
            self.cut_wells(level);
        }
    }

    /// Cut every Open Below room of `level` out of the room it lies in.
    fn cut_wells(&mut self, level: u32) {
        let wells: Vec<Vec<Vec2>> =
            self.rooms.iter().filter(|r| r.level == level && r.room_type == RoomType::OpenBelow).map(|r| r.polygon.clone()).collect();
        for well in wells {
            let Some(p) = cadcraft_geom::region::interior_point(&well) else { continue };
            let holds = |r: &super::Room| {
                r.level == level && r.room_type != RoomType::OpenBelow && r.polygon.len() > 2 && cadcraft_geom::point_in_polygon(&r.polygon, p)
            };
            if let Some(r) = self.rooms.iter_mut().find(|r| holds(r))
                && !r.holes.iter().any(|h| same_corners(h, &well) || cadcraft_geom::point_in_polygon(h, p))
            {
                r.holes.push(well);
            }
        }
    }

    /// Give the copies in `now` (by what each is a copy of) their originals' paint.
    pub fn copy_paint(&mut self, now: &HashMap<ObjectId, ArchId>) {
        let copies = self.paint_of_copies(now);
        self.paints.extend(copies);
    }

    /// The paint of the copies in `now` (by what each is a copy of), after that of their originals here.
    pub fn paint_of_copies(&self, now: &HashMap<ObjectId, ArchId>) -> Vec<(String, super::Paint)> {
        let new = |kind: &'static str, id: ArchId| now.get(&(kind, id)).copied();
        self.paints
            .iter()
            .filter_map(|(key, paint)| {
                let surface = match Surface::parse(key)? {
                    Surface::WallSide { wall, side } => Surface::WallSide { wall: new("wall", wall)?, side },
                    Surface::RoomFloor(r) => Surface::RoomFloor(new("room", r)?),
                    Surface::RoomCeiling(r) => Surface::RoomCeiling(new("room", r)?),
                    Surface::Roof(r) => Surface::Roof(new("roof", r)?),
                    Surface::RoofPart { roof, part } => Surface::RoofPart { roof: new("roof", roof)?, part },
                    Surface::Cabinet { cabinet, part } => Surface::Cabinet { cabinet: new("cabinet", cabinet)?, part },
                    Surface::Fixture(f) => Surface::Fixture(new("fixture", f)?),
                    Surface::Countertop(c) => Surface::Countertop(new("countertop", c)?),
                    Surface::Backsplash(b) => Surface::Backsplash(new("backsplash", b)?),
                    Surface::Electrical(e) => Surface::Electrical(new("electrical", e)?),
                    Surface::RoomMolding { room, kind } => Surface::RoomMolding { room: new("room", room)?, kind },
                    Surface::MoldingLine(l) => Surface::MoldingLine(new("moldingline", l)?),
                    Surface::Casing(o) => Surface::Casing(new("opening", o)?),
                    Surface::Opening { opening, part } => Surface::Opening { opening: new("opening", opening)?, part },
                    // The site is one and is never copied.
                    Surface::Furnishing { .. } | Surface::Terrain | Surface::Path(_) => return None,
                };
                Some((surface.key(), paint.clone()))
            })
            .collect()
    }

    /// The furnishings set in, on or against the objects `objs` (a sink in a cabinet, a picture on a wall).
    pub fn furnishings_on(&self, objs: &[ObjectId]) -> Vec<ArchId> {
        let mut on: Vec<ArchId> = Vec::new();
        let has = |kind, id: ArchId| objs.contains(&(kind, id));
        for f in &self.furnishings {
            if match f.host {
                FurnishingHost::Wall { wall } => has("wall", wall),
                FurnishingHost::Cabinet { cabinet } => has("cabinet", cabinet),
                FurnishingHost::Gap { left, right } => has("cabinet", left) && has("cabinet", right),
                _ => false,
            } {
                on.push(f.id);
            }
        }
        // A faucet goes with its sink.
        let sinks = on.clone();
        on.extend(
            self.furnishings.iter().filter(|f| matches!(f.host, FurnishingHost::Sink { furnishing } if sinks.contains(&furnishing))).map(|f| f.id),
        );
        on
    }
}

fn same_corners(a: &[Vec2], b: &[Vec2]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| q.near(*p, 1e-6)))
}

#[cfg(test)]
mod tests {
    use super::super::frame_edits;
    use super::super::{Opening, OpeningKind, Wall, WallFraming};
    use super::*;

    /// A mirrored copy of a wall has its framing edits reversed, and the opening IDs
    /// in the edits are updated to the copy's openings.
    #[test]
    fn a_mirrored_copy_has_the_changes_mirrored_on_its_own_openings() {
        let mut model = ArchModel::default();
        let wall_id = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), ..Default::default() });
        model.walls[0].framing = Some(Box::new(WallFraming::default()));
        let opening_id = model.push_opening(Opening { host: wall_id, offset: 5.0, ..Default::default() });
        model.walls[0].framing.as_mut().expect("wall framing").edits.push(frame_edits::MemberEdit::Change {
            on: frame_edits::PieceRef {
                role: "stud".into(),
                place: frame_edits::EditPlace::Opening { opening: opening_id, side: frame_edits::EditSide::Left },
                nth: 0,
            },
            to: None,
            size: None,
        });

        let m = cadcraft_geom::Mat3::scale(-1.0, 1.0);
        let placing = Placing::new(&m).expect("placing");
        let objs = vec![("wall", wall_id), ("opening", opening_id)];
        let placed = model.transform_objects(&objs, &placing, true);

        let new_wall_id = placed.of("wall", wall_id).expect("new wall");
        let new_opening_id = placed.of("opening", opening_id).expect("new opening");
        let new_wall = model.wall(new_wall_id).expect("new wall");
        assert_eq!(new_wall.framing.as_ref().expect("wall framing").edits.len(), 1);
        if let frame_edits::MemberEdit::Change { on, .. } = &new_wall.framing.as_ref().expect("wall framing").edits[0] {
            if let frame_edits::EditPlace::Opening { opening, side } = &on.place {
                assert_eq!(*opening, new_opening_id);
                assert_eq!(*side, frame_edits::EditSide::Right);
            } else {
                panic!("expected Opening place");
            }
        } else {
            panic!("expected Change edit");
        }
    }

    #[test]
    fn a_mirrored_double_door_copy_forgets_the_two_it_was_joined_from() {
        let mut model = ArchModel::default();
        let wall = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), ..Wall::default() });
        model.push_opening(Opening::new(wall, 1.0, 0.9, 2.1, OpeningKind::Door));
        model.push_opening(Opening::new(wall, 2.0, 0.9, 2.1, OpeningKind::Door));
        let joined = model.push_opening(Opening {
            host: wall,
            offset: 1.0,
            width: 1.8,
            height: 2.1,
            kind: OpeningKind::Door,
            joined: Some(Box::new(super::super::JoinedDoors { doors: [model.openings[0].clone(), model.openings[1].clone()], ..Default::default() })),
            ..Opening::default()
        });
        let placing = Placing::new(&Mat3::scale(-1.0, 1.0)).expect("placing");
        let placed = model.transform_objects(&[("wall", wall), ("opening", joined)], &placing, true);
        let new_opening = placed.of("opening", joined).expect("new opening");
        let copy = model.opening(new_opening).expect("copied opening");
        assert!(copy.joined.is_none(), "a mirrored copy must not keep stored hinges: {copy:?}");
        assert!((copy.offset - 9.0).abs() < 1e-9, "the mirrored offset is wrong: {}", copy.offset);
    }

    #[test]
    fn a_plain_copy_keeps_the_two_doors_a_double_door_was_joined_from() {
        let mut model = ArchModel::default();
        let wall = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), ..Wall::default() });
        model.push_opening(Opening::new(wall, 1.0, 0.9, 2.1, OpeningKind::Door));
        model.push_opening(Opening::new(wall, 2.0, 0.9, 2.1, OpeningKind::Door));
        let joined = model.push_opening(Opening {
            host: wall,
            offset: 1.0,
            width: 1.8,
            height: 2.1,
            kind: OpeningKind::Door,
            joined: Some(Box::new(super::super::JoinedDoors { doors: [model.openings[0].clone(), model.openings[1].clone()], ..Default::default() })),
            ..Opening::default()
        });
        let placing = Placing::new(&Mat3::scale(1.0, 1.0)).expect("placing");
        let placed = model.transform_objects(&[("wall", wall), ("opening", joined)], &placing, true);
        let new_opening = placed.of("opening", joined).expect("new opening");
        let copy = model.opening(new_opening).expect("copied opening");
        let kept = copy.joined.as_ref().expect("a plain copy keeps its joined doors");
        assert_eq!(kept.doors[0].offset, 1.0);
        assert_eq!(kept.doors[1].offset, 2.0);
    }

    /// A move is not a mirror: a wall that only moves keeps its joined door, its two doors' offsets,
    /// its hinge and its swing, and the opening lands on the moved wall at the same offset.
    #[test]
    fn a_moved_wall_keeps_the_two_doors_its_double_door_was_joined_from() {
        let mut model = ArchModel::default();
        let wall = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), ..Wall::default() });
        model.push_opening(Opening::new(wall, 1.0, 0.9, 2.1, OpeningKind::Door));
        model.push_opening(Opening::new(wall, 2.0, 0.9, 2.1, OpeningKind::Door));
        let mut joined = Opening::new(wall, 1.0, 1.8, 2.1, OpeningKind::Door);
        joined.hinge = Hinge::Right;
        joined.swing = Swing::Out;
        joined.joined = Some(Box::new(super::super::JoinedDoors {
            doors: [Opening::new(wall, 1.0, 0.9, 2.1, OpeningKind::Door), Opening::new(wall, 2.0, 0.9, 2.1, OpeningKind::Door)],
            ..Default::default()
        }));
        let id = model.push_opening(joined);

        let m = Mat3::translate(Vec2::new(3.0, 4.0));
        let placed = model.transform_objects(&[("wall", wall), ("opening", id)], &Placing::new(&m).expect("placing"), false);
        let now_wall = model.wall(placed.of("wall", wall).expect("new wall")).expect("moved wall");
        assert_eq!((now_wall.start, now_wall.end), (Vec2::new(3.0, 4.0), Vec2::new(13.0, 4.0)));

        let copy = model.opening(placed.of("opening", id).expect("new opening")).expect("the moved door");
        let kept = copy.joined.as_ref().expect("a move keeps the two doors it was made of");
        assert_eq!((kept.doors[0].offset, kept.doors[1].offset), (1.0, 2.0));
        assert_eq!((copy.offset, copy.hinge, copy.swing), (1.0, Hinge::Right, Swing::Out));
        assert_eq!(copy.host, now_wall.id);
    }

    /// A mirrored door keeps the swing it was made with; only its hand across the wall turns.
    #[test]
    fn a_mirror_keeps_a_door_swing_and_turns_its_hand() {
        let mut o = Opening::new(ArchId(0), 1.0, 0.9, 2.1, OpeningKind::Door);
        o.swing = Swing::Out;
        o.hinge = Hinge::Left;
        let placing = Placing::new(&Mat3::scale(-1.0, 1.0)).expect("placing");
        placing.opening(&mut o, Vec2::new(1.0, 0.0), Vec2::new(-1.0, 0.0));
        assert_eq!(o.hinge, Hinge::Right);
        assert_eq!(o.swing, Swing::Out);
    }

    /// A mirrored opening turns its sides and face to the other side of the wall.
    #[test]
    fn a_mirror_turns_an_openings_faces_and_sides() {
        let mut o = Opening::new(ArchId(0), 1.0, 0.9, 1.2, OpeningKind::Window);
        o.face = Some(Side::Left);
        o.sill_sides.left = false;
        o.sill_sides.right = true;
        o.casing_sides.left = false;
        o.casing_sides.right = true;
        let placing = Placing::new(&Mat3::scale(-1.0, 1.0)).expect("placing");
        placing.opening(&mut o, Vec2::new(1.0, 0.0), Vec2::new(-1.0, 0.0));
        assert_eq!(o.face, Some(Side::Right));
        assert!((o.sill_sides.left, o.sill_sides.right) == (true, false));
        assert!((o.casing_sides.left, o.casing_sides.right) == (true, false));
    }

    /// A mirrored opening still forgets the doors it was joined from and meets the other wall end.
    #[test]
    fn a_mirror_forgets_joined_doors_and_turns_a_corner_end() {
        let mut o = Opening::new(ArchId(0), 1.0, 1.8, 2.1, OpeningKind::Door);
        o.joined = Some(Box::new(super::super::JoinedDoors::new([
            Opening::new(ArchId(0), 1.0, 0.9, 2.1, OpeningKind::Door),
            Opening::new(ArchId(0), 2.0, 0.9, 2.1, OpeningKind::Door),
        ])));
        o.corner = Some(Box::new(CornerWindow { other: ArchId(3), end: WallEnd::Start, ..CornerWindow::default() }));
        let placing = Placing::new(&Mat3::scale(-1.0, 1.0)).expect("placing");
        placing.opening(&mut o, Vec2::new(1.0, 0.0), Vec2::new(-1.0, 0.0));
        assert!(o.joined.is_none());
        assert_eq!(o.corner.as_ref().map(|c| c.end), Some(WallEnd::End));
    }
}

impl Placing {
    /// A mirrored wall runs the other way, so its outside face and every "left" stay what they were.
    fn wall(&self, w: &mut super::Wall) {
        self.at(&mut w.start);
        self.at(&mut w.end);
        if self.mirror {
            std::mem::swap(&mut w.start, &mut w.end);
            std::mem::swap(&mut w.join_start, &mut w.join_end);
            w.curve = w.curve.map(|c| c.mirrored().reversed());
        }
    }

    fn roof(&self, r: &mut super::Roof) {
        for p in &mut r.planes {
            self.outline(&mut p.ring);
            let [ax, ay, bx, by] = p.base_edge;
            let (mut a, mut b) = (Vec2::new(ax, ay), Vec2::new(bx, by));
            self.at(&mut a);
            self.at(&mut b);
            if self.mirror {
                std::mem::swap(&mut a, &mut b);
            }
            p.base_edge = [a.x, a.y, b.x, b.y];
        }
        for e in &mut r.edges {
            self.at(&mut e.a);
            self.at(&mut e.b);
        }
    }

    /// Transform a room in place, as [`ArchModel::transform_objects`] does for a room that
    /// goes whole: the outline, its holes and the directions of its deck boards, beams and
    /// framing. The id, name, finishes and heights stay.
    pub fn transform_room(&self, r: &mut super::Room) {
        self.ring(&mut r.polygon, &mut r.deck_rails);
        r.holes.iter_mut().for_each(|h| self.outline(h));
        r.deck_boards = r.deck_boards.map(|a| self.degrees(a).rem_euclid(180.0));
        if let Some(c) = &mut r.ceiling_beams {
            c.direction = c.direction.map(|a| self.degrees(a).rem_euclid(180.0));
        }
        if let Some(f) = &mut r.framing {
            for way in [&mut f.joist_direction, &mut f.ceiling_joist_direction] {
                *way = way.map(|a| self.degrees(a).rem_euclid(180.0));
            }
        }
    }

    /// Transform a roof in place, as [`ArchModel::transform_objects`] does for a roof that
    /// goes whole. The id, pitch, covering and shape stay; a manual roof stays manual and a
    /// hand-edited one stays hand-edited.
    pub fn transform_roof(&self, r: &mut super::Roof) {
        self.roof(r);
        r.framing.iter_mut().flat_map(|f| &mut f.planes).for_each(|p| self.at(&mut p.at));
        r.hand_edited = !r.manual;
    }
}
