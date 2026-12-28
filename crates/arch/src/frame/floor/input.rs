//! What the frame of a floor is laid out from: the outline of its level, what stands under every edge of it, the walls
//! and beams it lies on, the rooms over it and the holes in it.

use std::collections::BTreeMap;
use std::sync::Arc;

use cadcraft_doc::arch::{ArchId, ArchModel, Foundation, FoundationKind, Level, LevelKind, Room, RoomType, STEM_THICKNESS, Wall};
use cadcraft_geom::{Vec2, point_in_polygon};

use super::area::{Along, sides};
use super::{Below, FloorIn, Outline, RoomOver, Side, Without};
use crate::frame::Timber;
use crate::frame::meet::{INNER_COVER, Strip, bounds, near, stud_size};
use crate::frame::storeys::{INTO, OVER, carries, on_it, runs_on};
use crate::roof::{Footprint, FootprintEdge};

/// The most a wall under a floor may stand out past the one over it, or in from it, and still be under it (m).
const OUT_OF_LINE: f64 = 0.05;
/// Two walls this near each other meet (m).
const JOINED: f64 = 0.02;
/// Two walls run alongside when the sine of the angle between them is under this.
const ALONGSIDE: f64 = 0.02;
/// Past the ends of its line a wall goes on round the corner (m).
const ROUND_THE_CORNER: f64 = 0.2;
/// How far over the ground a floor over another level can lie and still stand on a foundation of its own, as in a house
/// on two heights: less than a storey (m).
const OVER_GROUND: f64 = 1.8;
/// Two directions of a curved wall this near are one, as a sine: its pieces are not those of the wall over it.
const ROUND: f64 = 0.2;
/// The shortest stretch of an edge with something else under it than the rest (m).
const STRETCH: f64 = 0.3;

/// Every wall as a strip of timber, by its id.
pub(in crate::frame) type Strips<'a> = BTreeMap<ArchId, (&'a Wall, Vec<&'a Strip>)>;

/// The outer footprints of a level.
type Prints<'a> = dyn FnMut(u32) -> Arc<Vec<Footprint>> + 'a;

/// Whether `room` has a floor that can be framed: a deck has a frame of its own, an open part no floor.
pub(in crate::frame) fn has_joists(room: &Room) -> bool {
    room.room_type.has_floor() && room.room_type != RoomType::Deck
}

/// Whether no wall and no room of `model` is on a level under `level`.
fn is_lowest(model: &ArchModel, level: &Level) -> bool {
    let lower = |index: u32| model.level(index).is_some_and(|o| o.elevation < level.elevation - 1e-6);
    !(model.walls.iter().any(|w| lower(w.base_level)) || model.rooms.iter().any(|r| lower(r.level)))
}

/// Whether the outside wall `w` has nothing under it but what a foundation of its level gives it.
fn is_founded(model: &ArchModel, w: &Wall, lowest: bool) -> bool {
    lowest || !crate::foundation::has_level_below(model, w)
}

/// The kinds of the foundations of `level` that hold something: all under the lowest one, and over others those with an
/// outside wall that has none under it and a floor near the ground, or a stem wall that is drawn down into it. One made
/// for a whole house stands on every level with such a wall, also far up.
fn foundations(model: &ArchModel, level: u32) -> Vec<FoundationKind> {
    let of_level = model.foundations.iter().filter(|f| f.level == level);
    let Some(floor) = model.level(level).filter(|_| of_level.clone().next().is_some()) else { return Vec::new() };
    if is_lowest(model, floor) {
        return of_level.map(|f| f.kind).collect();
    }
    let outside = |w: &&Wall| w.exterior && !w.divider && !w.retaining && w.base_level == level;
    let walls: Vec<&Wall> = model.walls.iter().filter(outside).collect();
    if !walls.is_empty() && !walls.iter().any(|w| is_founded(model, w, false)) {
        return Vec::new();
    }
    let at: Vec<Vec2> = walls.iter().map(|w| w.start.mid(w.end)).collect();
    let ground = crate::grade::highest(model, &at);
    let low = floor.elevation <= ground + OVER_GROUND;
    let reaches = |f: &&Foundation| f.kind == FoundationKind::Stem && floor.elevation - f.footing_depth <= ground;
    of_level.filter(|f| low || reaches(f)).map(|f| f.kind).collect()
}

/// Whether the floor of `level` lies on the ground: on a slab, or as the floor of a basement.
pub(in crate::frame) fn is_on_ground(model: &ArchModel, level: u32) -> bool {
    let founded = foundations(model, level);
    if founded.contains(&FoundationKind::Slab) {
        return true;
    }
    let Some(l) = model.level(level) else { return false };
    let lowest = !model.walls.iter().any(|w| w.bottom_z(&model.levels) < l.elevation - OVER);
    (lowest || !founded.is_empty()) && crate::foundation::is_basement_level(model, level)
}

/// Whether the floor of `level` has a frame of its own, going by the level alone.
pub(in crate::frame) fn is_framed(model: &ArchModel, level: u32) -> bool {
    model.level(level).is_some_and(|l| l.kind != LevelKind::Landing) && !is_on_ground(model, level)
}

/// What every floor of `model` is laid out from, by the index of its level.
pub(in crate::frame) fn inputs(model: &ArchModel, timber: &Timber, strips: &Strips, prints: &mut Prints) -> Vec<(ArchId, FloorIn)> {
    let mut seen: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    for l in &model.levels {
        let usable = l.elevation.is_finite() && l.structure.is_finite();
        if seen.contains(&l.index) || !usable || is_on_ground(model, l.index) {
            continue;
        }
        seen.push(l.index);
        out.extend(input(model, timber, strips, &prints(l.index), l).map(|i| (ArchId(l.index), i)));
    }
    out
}

fn input(model: &ArchModel, timber: &Timber, strips: &Strips, prints: &[Footprint], l: &Level) -> Option<FloorIn> {
    let rooms: Vec<&Room> = model
        .rooms
        .iter()
        .filter(|r| r.level == l.index && has_joists(r) && r.polygon.len() >= 3 && r.polygon.iter().all(|p| p.is_finite()))
        .collect();
    if prints.is_empty() && rooms.is_empty() {
        return None;
    }
    let name = if l.name.is_empty() { format!("level {}", l.index) } else { l.name.clone() };
    if l.kind == LevelKind::Landing {
        return Some(FloorIn { level: l.index, name, without: Without::Landing, ..Default::default() });
    }
    let below = below(model, strips, l);
    let stem = foundations(model, l.index).contains(&FoundationKind::Stem);
    let site = Site { model, timber, strips, below: &below, level: l, stem, lowest: stem && is_lowest(model, l) };
    let mut outlines: Vec<Outline> = prints.iter().map(|p| site.building(p)).collect();
    let mut over = Vec::with_capacity(rooms.len());
    for r in rooms {
        let ring = crate::poly::ensure_ccw(&r.polygon);
        let inside = cadcraft_geom::region::interior_point(&ring).is_some_and(|p| prints.iter().any(|f| point_in_polygon(&f.outer, p)));
        if !inside {
            outlines.push(Outline { room: Some(r.id), ..site.room(&ring, prints) });
        }
        let framing = r.framing.as_deref().filter(|f| f.check().is_ok()).cloned();
        over.push(RoomOver { id: r.id, out: site.walls_round(&ring), ring, offset: crate::floor::room_offset(r), framing });
    }
    let (wells, stairs) = holes(model, l.index);
    let lower = model.levels.iter().filter(|o| o.elevation < l.elevation - OVER && model.walls.iter().any(|w| w.base_level == o.index));
    let ceiling = lower.max_by(|a, b| a.elevation.total_cmp(&b.elevation)).map(|o| o.elevation + o.ceiling_height);
    Some(FloorIn {
        level: l.index,
        name,
        top: l.elevation,
        structure: l.structure,
        ceiling,
        outlines,
        rooms: over,
        stairs,
        wells,
        below,
        ..Default::default()
    })
}

/// The holes in the floor of `level`: the stairs that come up through it, then the parts left open; and how many of
/// them are stairs'.
pub(super) fn holes(model: &ArchModel, level: u32) -> (Vec<Vec<Vec2>>, usize) {
    let stairs = model.stairs.iter().filter(|s| s.to_level == level).map(|s| (&s.well, true));
    let open = model.rooms.iter().filter(|r| r.level == level && r.room_type == RoomType::OpenBelow).map(|r| (&r.polygon, false));
    let mut out: Vec<Vec<Vec2>> = Vec::new();
    let mut of_stairs = 0;
    for (ring, stair) in stairs.chain(open).filter(|(r, _)| r.len() >= 3 && r.iter().all(|p| p.is_finite())) {
        let ring = crate::poly::ensure_ccw(ring);
        let same = |o: &Vec<Vec2>| o.len() == ring.len() && ring.iter().all(|p| o.iter().any(|q| q.dist(*p) < 1e-4));
        if !out.iter().any(same) && crate::poly::is_simple(&ring) {
            out.push(ring);
            of_stairs += usize::from(stair);
        }
    }
    (out, of_stairs)
}

/// The walls and beams under the floor of `l`, in an order that does not depend on how they were drawn.
fn below(model: &ArchModel, strips: &Strips, l: &Level) -> Vec<Below> {
    let mut out = Vec::new();
    // The line of every wall with its heights, for what meets it.
    let of_wall = |(w, list): &(&Wall, Vec<&Strip>)| {
        let reach = w.thickness / 2.0 + JOINED;
        list.iter().map(|s| (bounds(s.ends().0, s.ends().1, reach), s.ends(), reach, s.heights(), w.id)).collect::<Vec<_>>()
    };
    let lines: Vec<_> = strips.values().filter(|(w, _)| !w.divider).flat_map(of_wall).collect();
    for (w, list) in strips.values() {
        for s in list {
            let (foot, top) = s.heights();
            if w.divider || w.retaining || !(foot < l.elevation - OVER) {
                continue;
            }
            // Another storey that stands on it ends it there, however high it is drawn.
            let stood_on = || {
                let over = |(o, on): &(&Wall, Vec<&Strip>)| {
                    o.base_level == l.index && !o.divider && on.first().is_some_and(|o_at| on_it(w, (foot, top), o, o_at.heights().0))
                };
                strips.values().any(over)
            };
            let up_to_it = carries(model, w, (foot, top), l);
            let goes_on = runs_on(model, w).is_some_and(|o| o.base_level == l.index) && s.has_studs();
            let through = goes_on || (top > l.elevation + INTO && !(w.curve.is_none() && stood_on()));
            if !(up_to_it || through || (w.curve.is_none() && top > l.elevation && stood_on())) {
                continue;
            }
            let (a, b, half) = s.timber();
            let own = super::super::own(w).and_then(|f| f.bearing);
            let bears = own.or(w.exterior.then_some(true));
            let concrete = !s.has_studs() && (w.cast.is_some() || model.is_concrete_wall(w));
            let bare = w.thickness - 2.0 * half;
            let cover = if w.exterior && s.has_studs() { (bare - INNER_COVER, INNER_COVER) } else { (bare / 2.0, bare / 2.0) };
            // Where it meets another wall under the floor its timber goes on into the corner.
            let meets = |p: Vec2| {
                let at = bounds(p, p, 0.0);
                w.exterior
                    || lines.iter().any(|(around, (a, b), reach, z, id)| {
                        near(around, &at) && *id != w.id && z.0 < top && z.1 > foot + OVER && crate::poly::point_segment_dist(p, *a, *b) < *reach
                    })
            };
            let more = (b - a).normalized() * half;
            let (from, to) = s.ends();
            let a = if !through && meets(from) { a - more } else { a };
            let b = if !through && meets(to) { b + more } else { b };
            let curved = w.is_curved();
            out.push(Below { wall: Some(w.id), a, b, half, bears, through, concrete, curved, cover, z: (foot, top), ..Default::default() });
        }
    }
    for b in model.beams.iter().filter(|b| b.curve.is_none() && b.check().is_ok()) {
        // A girder under the lowest floor belongs to its level.
        let Some(on) = model.level(b.level).filter(|o| o.index == l.index || o.elevation < l.elevation - OVER) else { continue };
        let foot = on.elevation + model.beam_bottom(b);
        let top = foot + b.depth;
        if on.index == l.index && top > l.elevation {
            continue;
        }
        if top > l.elevation - l.structure - OVER && foot < l.elevation {
            let over = (b.end - b.start).normalized() * b.parts.overhang;
            let ends = (b.start - over, b.end + over);
            out.push(Below { beam: Some(b.id), a: ends.0, b: ends.1, half: b.width / 2.0, bears: Some(true), z: (foot, top), ..Default::default() });
        }
    }
    for b in &mut out {
        if (b.a.x, b.a.y) > (b.b.x, b.b.y) {
            std::mem::swap(&mut b.a, &mut b.b);
        }
    }
    out.sort_by(|p, q| p.a.x.total_cmp(&q.a.x).then(p.a.y.total_cmp(&q.a.y)).then(p.b.x.total_cmp(&q.b.x)).then(p.b.y.total_cmp(&q.b.y)));
    out
}

/// What the outlines of one level are worked out from.
struct Site<'a> {
    model: &'a ArchModel,
    timber: &'a Timber,
    strips: &'a Strips<'a>,
    below: &'a [Below],
    level: &'a Level,
    /// Whether a stem wall stands under the walls that have nothing else under them.
    stem: bool,
    lowest: bool,
}

/// A stretch of an edge with a wall or a beam under it: from and to along the edge, how far in the middle of its timber
/// is, and which one.
struct Stretch<'a> {
    u: (f64, f64),
    mid: f64,
    on: &'a Below,
}

impl Site<'_> {
    /// Whether a stem wall stands under `w` where nothing else does.
    fn on_stem(&self, w: &Wall) -> bool {
        self.stem && is_founded(self.model, w, self.lowest)
    }

    /// Everything under the edge from `a` to `b` of a floor whose wall there is `thick`.
    fn under(&self, (a, b): (Vec2, Vec2), thick: f64) -> Vec<Stretch<'_>> {
        let dir = (b - a).normalized();
        let len = a.dist(b);
        let one = |on: &'_ Below| {
            let mid = (on.a.mid(on.b) - a).dot(dir.perp());
            let turn = if on.curved { ROUND } else { ALONGSIDE };
            if mid + on.half < -OUT_OF_LINE || mid - on.half > thick + OUT_OF_LINE || dir.cross((on.b - on.a).normalized()).abs() > turn {
                return None;
            }
            let (p, q) = ((on.a - a).dot(dir), (on.b - a).dot(dir));
            let u = ((p.min(q) - ROUND_THE_CORNER).max(0.0), (p.max(q) + ROUND_THE_CORNER).min(len));
            (u.1 - u.0 > STRETCH.min(len * 0.9)).then_some((u, mid))
        };
        self.below.iter().filter_map(|on| one(on).map(|(u, mid)| Stretch { u, mid, on })).collect()
    }

    /// The strip of the wall `id` along the edge from `a` to `b`, by how far in its middle lies, and half its timber.
    fn strip(&self, id: ArchId, (a, b): (Vec2, Vec2)) -> Option<(f64, f64, &Strip)> {
        let dir = (b - a).normalized();
        let (_, list) = self.strips.get(&id)?;
        let near = |s: &&&Strip| {
            let (p, q, _) = s.timber();
            crate::poly::point_segment_dist(a.mid(b), p, q)
        };
        let s = *list.iter().min_by(|x, y| near(x).total_cmp(&near(y)))?;
        let (p, q, half) = s.timber();
        Some(((p.mid(q) - a).dot(dir.perp()), half, s))
    }

    /// How far in from its outer face the studs of the outside wall `w` would stand if it had any: as in a straight one
    /// that is as thick.
    fn as_with_studs(&self, w: &Wall) -> f64 {
        let asked = super::super::own(w).and_then(|f| f.stud.as_ref()).unwrap_or(&self.timber.layout.exterior_stud);
        stud_size(w, asked, self.timber.standard).map_or(0.0, |s| (w.thickness - INNER_COVER - s.depth).max(0.0))
    }

    fn building(&self, print: &Footprint) -> Outline {
        let stands_on_nothing = !print.edges.iter().any(|e| !self.under((e.a, e.b), 0.2).is_empty()) && !self.crossed(&print.outer);
        let walls: Vec<(&Wall, Vec2, Vec2)> = print.edges.iter().flat_map(|e| self.walls_along(e)).collect();
        let stem = walls.iter().any(|w| self.on_stem(w.0));
        let mut out = Outline { stem, bare: stands_on_nothing && !stem, ..Default::default() };
        for (wall, a, b) in walls {
            let passes = self.strip(wall.id, (a, b)).filter(|(.., s)| s.heights().0 < self.level.elevation - OVER);
            match passes {
                // Its studs go on up past the floor.
                Some((mid, half, _)) => {
                    let side = Side { a, b, wall: Some(wall.id), inset: mid + half, along: Along::Ledger, held: true, ..Default::default() };
                    out.sides.push(side);
                }
                None => self.edge(&mut out, (a, b), wall),
            }
        }
        out
    }

    /// The walls of the level whose outer face is along the edge `e` of its outline, each with its part of the edge:
    /// walls in one line make one edge.
    fn walls_along(&self, e: &FootprintEdge) -> Vec<(&Wall, Vec2, Vec2)> {
        let (len, dir) = (e.a.dist(e.b), (e.b - e.a).normalized());
        let mut found: Vec<(f64, f64, &Wall)> = Vec::new();
        for (w, list) in self.strips.values().filter(|(w, _)| w.exterior && on_level(w, self.level)) {
            for (p, q) in list.iter().map(|s| s.ends()) {
                let off = (p.mid(q) - e.a).dot(dir.perp()) - w.thickness / 2.0;
                let (u, v) = ((p - e.a).dot(dir), (q - e.a).dot(dir));
                let (u, v) = (u.min(v).max(0.0), u.max(v).min(len));
                if off.abs() < 1e-3 && v - u > STRETCH.min(len * 0.9) && dir.cross((q - p).normalized()).abs() < ALONGSIDE {
                    found.push((u, v, *w));
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)).then(a.2.id.cmp(&b.2.id)));
        // One that begins within the one before it begins where that ends.
        let mut out: Vec<(f64, &Wall)> = Vec::new();
        let mut to = 0.0;
        for (u, v, w) in found {
            if v > to + STRETCH.min(len * 0.9) {
                out.push((if out.is_empty() { 0.0 } else { u.max(to) }, w));
                to = v;
            }
        }
        // A step so short that no wall lies along much of it, or a piece of a curved wall.
        if out.is_empty() {
            let own = self.strips.get(&e.wall).map(|w| w.0);
            let near = || {
                let off = |w: &&Wall| crate::poly::point_segment_dist(e.a.mid(e.b), w.start, w.end);
                let outside = self.strips.values().map(|w| w.0).filter(|w| w.exterior && on_level(w, self.level));
                outside.min_by(|v, w| off(v).total_cmp(&off(w)).then(v.id.cmp(&w.id)))
            };
            out.extend(own.or_else(near).map(|w| (0.0, w)));
        }
        let ends: Vec<f64> = out.iter().skip(1).map(|x| x.0).chain([len]).collect();
        out.iter().zip(ends).map(|((u, w), v)| (*w, e.a + dir * *u, if v >= len { e.b } else { e.a + dir * v })).collect()
    }

    /// Whether some wall or beam under the floor runs inside `ring`.
    fn crossed(&self, ring: &[Vec2]) -> bool {
        self.below.iter().any(|b| point_in_polygon(ring, b.a.mid(b.b)))
    }

    /// The edge from `a` to `b` of a building, along the outer face of `wall`, in stretches with the same under them.
    fn edge(&self, out: &mut Outline, (a, b): (Vec2, Vec2), wall: &Wall) {
        let (len, dir) = (a.dist(b), (b - a).normalized());
        let unders = self.under((a, b), wall.thickness);
        // From the outer face to both faces of the studs of the wall itself.
        let studs = self.strip(wall.id, (a, b)).filter(|(.., s)| s.has_studs()).map(|(mid, half, _)| (mid - half, mid + half));
        let sill = self.timber.standard.layout().exterior_stud.depth;
        // A curved wall has none: the floor goes as far out as over one that has.
        let own = studs.map_or(if wall.is_curved() { self.as_with_studs(wall) } else { 0.0 }, |s| s.0).max(0.0);
        let stem = self.on_stem(wall);
        let long = |s: &&Stretch| s.u.1 - s.u.0;
        let main = unders.iter().filter(|s| !s.on.through).max_by(|p, q| long(p).total_cmp(&long(q)).then(q.mid.total_cmp(&p.mid)));
        let through = unders.iter().filter(|s| s.on.through).max_by(|p, q| long(p).total_cmp(&long(q)));
        if let Some(t) = through.filter(|t| main.is_none_or(|m| long(&m) < long(t))) {
            let side = Side { a, b, wall: Some(wall.id), inset: t.mid + t.on.half, along: Along::Ledger, held: true, ..Default::default() };
            return out.sides.push(side);
        }
        let inset = match main {
            Some(m) if m.on.concrete => (m.mid - m.on.half).max(0.0) + own.min(2.0 * m.on.half - sill).max(0.0),
            // As in a wall with studs.
            Some(m) if m.on.curved => {
                let under = m.on.wall.and_then(|id| self.strips.get(&id)).map_or(0.0, |(w, _)| self.as_with_studs(w));
                under + m.mid - m.on.half
            }
            // The rim stands over the outer side of the studs, or in the middle of a beam.
            Some(m) if m.on.wall.is_some() => m.mid - m.on.half,
            _ if stem => own.min(STEM_THICKNESS - sill).max(0.0),
            _ => own,
        };
        let mut cuts: Vec<f64> = unders.iter().filter(|s| !s.on.through).flat_map(|s| [s.u.0, s.u.1]).chain([0.0, len]).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|b, a| *b - *a < STRETCH);
        match cuts.last_mut() {
            Some(last) if *last > 0.0 => *last = len,
            _ => cuts = vec![0.0, len],
        }
        for (u, v) in cuts.windows(2).map(|w| (w[0], w[1])) {
            let mid = (u + v) / 2.0;
            let on = unders.iter().filter(|s| !s.on.through).find(|s| s.u.0 <= mid && mid <= s.u.1);
            let concrete = match on {
                Some(s) => s.on.concrete.then_some(s.on.z.1),
                None => stem.then_some(self.level.elevation - self.level.structure),
            };
            let held = on.is_some() || stem || out.bare;
            let inner = on.filter(|s| s.on.concrete).map(|s| s.mid + s.on.half).or((on.is_none() && stem).then_some(STEM_THICKNESS));
            let past = studs.zip(inner).map_or(0.0, |(s, inner)| (s.1 - inner).max(0.0));
            let (p, q) = (a + dir * u, a + dir * v);
            let reach = if held { None } else { self.reach(p.mid(q), dir.perp(), f64::NEG_INFINITY) };
            let side = Side { a: p, b: q, wall: Some(wall.id), inset, along: Along::Rim, held, concrete, reach, past };
            // Two walls under it that make no difference are one.
            match out.sides.last_mut().filter(|l| u > 0.0 && Side { a: p, b: q, ..**l } == side) {
                Some(last) => last.b = q,
                None => out.sides.push(side),
            }
        }
    }

    /// How far the nearest wall or beam under the floor is from `p` along `inwards`, below zero on the other side, and no
    /// nearer than `least`.
    fn reach(&self, p: Vec2, inwards: Vec2, least: f64) -> Option<f64> {
        let along = inwards.perp();
        let at = |b: &Below| {
            let (s, t) = ((b.a - p).dot(along), (b.b - p).dot(along));
            let u = (b.a - p).dot(inwards) + (b.b - b.a).dot(inwards) * (s / (s - t));
            ((s > 0.0) != (t > 0.0)).then_some(if u >= 0.0 { u - b.half - b.cover.0 } else { u + b.half + b.cover.1 })
        };
        let near = |b: &&Below| b.bears != Some(false) && !b.through;
        self.below.iter().filter(near).filter_map(at).filter(|u| *u >= least).min_by(|a, b| a.abs().total_cmp(&b.abs()))
    }

    /// The walls of the level round `ring`, the floor of a room: how far out their middles are, 0 where there is none.
    fn walls_round(&self, ring: &[Vec2]) -> Vec<f64> {
        let one = |(a, b): (Vec2, Vec2)| {
            let (dir, len) = ((b - a).normalized(), a.dist(b));
            let beside = |p: Vec2, q: Vec2| {
                let along = dir.cross((q - p).normalized()).abs() < ALONGSIDE;
                let u = ((p - a).dot(dir), (q - a).dot(dir));
                // Into the corners at its ends.
                let over = (u.0.max(u.1) + ROUND_THE_CORNER / 2.0).min(len) - (u.0.min(u.1) - ROUND_THE_CORNER / 2.0).max(0.0);
                (along && over > len / 2.0).then(|| -(p.mid(q) - a).dot(dir.perp()))
            };
            let of_level = self.strips.values().filter(|(w, _)| stands_on(w, self.level)).flat_map(|(w, list)| list.iter().map(move |s| (w, s)));
            let wall = of_level
                .filter_map(|(w, s)| beside(s.ends().0, s.ends().1).map(|d| (d, w)))
                .filter(|(d, w)| *d > 0.0 && *d < w.thickness / 2.0 + OUT_OF_LINE)
                .min_by(|x, y| x.0.total_cmp(&y.0));
            // An outside wall is at the edge of the floor: out past it, the outline ends it.
            if let Some((d, w)) = wall.filter(|(_, w)| w.exterior) {
                return d + w.thickness;
            }
            let middle = wall.map_or(0.0, |w| w.0);
            let under = self.below.iter().filter(|b| b.wall.is_some() && !b.through).filter_map(|b| beside(b.a, b.b));
            under
                .filter(|d| (d - middle).abs() < 0.15 && *d > -OUT_OF_LINE)
                .min_by(|x, y| (x - middle).abs().total_cmp(&(y - middle).abs()))
                .unwrap_or(middle)
        };
        sides(ring).map(one).collect()
    }

    /// A room that is in no building: its floor goes out over the walls round it.
    fn room(&self, ring: &[Vec2], prints: &[Footprint]) -> Outline {
        // A stem wall stands under the walls of a building only.
        let bare = !self.crossed(ring) && sides(ring).all(|e| self.under(e, 0.0).is_empty());
        let mut out = Outline { bare, ..Default::default() };
        for (a, b) in sides(ring) {
            let (dir, mid) = ((b - a).normalized(), a.mid(b));
            let beside = |s: &Strip| -(s.ends().0.mid(s.ends().1) - a).dot(dir.perp());
            let of_level = self.strips.values().filter(|(w, _)| stands_on(w, self.level)).flat_map(|(w, list)| list.iter().map(move |s| (*w, *s)));
            let along = of_level.filter(|(w, s)| {
                let (p, q) = s.ends();
                dir.cross((q - p).normalized()).abs() < ALONGSIDE
                    && (0.0..w.thickness / 2.0 + OUT_OF_LINE).contains(&beside(s))
                    && crate::poly::point_segment_dist(mid, p, q) < w.thickness
            });
            let wall = along.min_by(|x, y| beside(x.1).total_cmp(&beside(y.1)));
            let past = |d: f64| mid - dir.perp() * d;
            let inset = match wall {
                // The house's own floor is there.
                Some((w, _)) if prints.iter().any(|f| point_in_polygon(&f.outer, past(w.thickness / 2.0))) => 0.0,
                // Half of a wall between two rooms.
                Some((w, s)) if crate::ceiling::room_at_point(self.model, self.level.index, past(w.thickness + 0.1)).is_some() => -beside(s),
                Some((w, s)) if s.has_studs() => {
                    let (.., half) = s.timber();
                    -(beside(s) + half).min(w.thickness)
                }
                Some((w, _)) => -w.thickness,
                None => 0.0,
            };
            let unders = self.under((a + dir.perp() * inset, b + dir.perp() * inset), -inset);
            let through = unders.iter().any(|s| s.on.through);
            let concrete = unders.iter().find(|s| s.on.concrete && !s.on.through).map(|s| s.on.z.1);
            let held = bare || !unders.is_empty();
            let along = if through { Along::Ledger } else { Along::Rim };
            let inset = if through { inset.max(0.0) } else { inset };
            // Beside a building its floor hangs on that one's.
            let beside = prints.iter().any(|f| point_in_polygon(&f.outer, past(0.1)));
            let reach = if held || beside { None } else { self.reach(mid, dir.perp(), 0.0) };
            out.sides.push(Side { a, b, wall: wall.map(|(w, _)| w.id), inset, along, held, concrete, reach, ..Default::default() });
        }
        out
    }
}

/// Whether `w` stands on `level` or goes past it.
fn on_level(w: &Wall, level: &Level) -> bool {
    !w.divider && (w.base_level == level.index || w.top_level.is_some())
}

/// Whether `w` stands on `level`.
fn stands_on(w: &Wall, level: &Level) -> bool {
    w.base_level == level.index && !w.divider
}
